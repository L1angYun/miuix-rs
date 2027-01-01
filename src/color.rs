// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of basic/ColorPalette.kt and basic/ColorPicker.kt.

//! Presets, a generated palette, and channel editors for the Miuix color spaces.
//!
//! ```
//! use miuix::{ColorPalette, ColorPicker, color::ColorSpace};
//! fn editor(ui: &mut egui::Ui, color: &mut egui::Color32) {
//!     ui.add(ColorPicker::new(color).color_space(ColorSpace::OkLch));
//!     ui.add(ColorPalette::grid(color).rows(7).hue_columns(12).show_preview(false));
//! }
//! ```

mod grid;
mod sliders;
mod visibility;

pub use sliders::{Checkerboard, ColorSlider, ColorSpace, HsvChannel, OkLabChannel, OkLchChannel};

use crate::{color_space::Hsv, controls::SliderHapticEffect, motion::spring, theme::Palette};
use egui::{
    Color32, CursorIcon, EventFilter, Key, Mesh, PointerButton, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};
use std::sync::{Arc, Weak};

// Compose retains RGB even at zero alpha. Color32 is premultiplied, so use
// the optional opaque binding (or the widget's cache) to recover those bytes.
struct ColorBinding<'a> {
    packed: &'a mut Color32,
    rgb: Option<&'a mut Color32>,
}

impl<'a> ColorBinding<'a> {
    fn new(packed: &'a mut Color32) -> Self {
        Self { packed, rgb: None }
    }

    fn base(&self, cached: Option<Color32>) -> Color32 {
        let color = *self.packed;
        if color.a() == 255 {
            return color;
        }
        self.rgb
            .as_deref()
            .copied()
            .or(cached)
            .filter(|&rgb| rgb.a() == 255 && with_alpha(rgb, color.a()) == color)
            .unwrap_or_else(|| with_alpha(color, 255))
    }

    fn finish(self, response: &mut Response, color: Color32, base: Color32, edited: bool) {
        let changed = *self.packed != color;
        if changed {
            *self.packed = color;
            response.mark_changed();
        }
        if (edited || changed)
            && let Some(rgb) = self.rgb
            && *rgb != base
        {
            *rgb = base;
            response.mark_changed();
        }
    }
}

/// Circular presets with [`Self::new`], or a continuous grid of tints and
/// shades with [`Self::grid`]. Swatch selection preserves opacity.
#[must_use = "add the palette to a Ui"]
pub struct ColorPalette<'a> {
    selected: ColorBinding<'a>,
    colors: &'a [Color32],
    grid: Option<grid::Grid>,
    corners: Option<crate::Squircle>,
    width: Option<f32>,
    preview: bool,
    alpha: bool,
}

impl<'a> ColorPalette<'a> {
    pub fn new(selected: &'a mut Color32, colors: &'a [Color32]) -> Self {
        Self {
            selected: ColorBinding::new(selected),
            colors,
            grid: None,
            corners: None,
            width: None,
            preview: false,
            alpha: false,
        }
    }

    /// Generate the Miuix palette with 7 rows, 12 hues and a gray column.
    /// The 26-point preview and alpha track are enabled by default.
    pub fn grid(selected: &'a mut Color32) -> Self {
        Self {
            selected: ColorBinding::new(selected),
            colors: &[],
            grid: Some(grid::Grid::default()),
            corners: None,
            width: None,
            preview: true,
            alpha: true,
        }
    }

    /// Bind the opaque RGB alongside the selected color. See [`ColorPicker::straight_rgb`].
    pub fn straight_rgb(mut self, rgb: &'a mut Color32) -> Self {
        self.selected.rgb = Some(rgb);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Number of tint and shade rows for the generated grid, clamped to 1–256.
    pub fn rows(mut self, rows: usize) -> Self {
        self.grid.get_or_insert_default().rows = rows.clamp(1, 256);
        self
    }

    /// Number of hues, clamped to 1–360, excluding the optional grayscale column.
    pub fn hue_columns(mut self, columns: usize) -> Self {
        self.grid.get_or_insert_default().hues = columns.clamp(1, 360);
        self
    }

    pub fn include_gray_column(mut self, enabled: bool) -> Self {
        self.grid.get_or_insert_default().gray = enabled;
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.grid.get_or_insert_default().radius = radius.max(0.);
        self
    }

    /// Use continuous corners on the generated grid, preview and alpha
    /// track (default). Disabling them preserves the radius and swatches.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.corners = Some(crate::Squircle::new(enabled));
        self
    }

    /// Reveal the preview from the top, including the gap below it.
    pub fn show_preview(mut self, enabled: bool) -> Self {
        self.preview = enabled;
        self
    }

    /// Reveal the opacity slider from the bottom. Hiding it preserves opacity.
    pub fn show_alpha(mut self, enabled: bool) -> Self {
        self.alpha = enabled;
        self
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

impl Widget for ColorPalette<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let extension = self
            .corners
            .unwrap_or_else(|| crate::Squircle::of(ui))
            .extension();
        if let Some(grid) = self.grid {
            return grid.show(
                ui,
                self.selected,
                self.width,
                self.preview,
                self.alpha,
                extension,
            );
        }
        if self.colors.is_empty() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        const PITCH: f32 = 42.0;
        const SIZE: f32 = 32.0;
        let width = self.width.unwrap_or(ui.available_width());
        let columns = (((width + PITCH - SIZE) / PITCH) as usize).clamp(1, self.colors.len());
        let rows = self.colors.len().div_ceil(columns);
        let size = vec2((columns - 1) as f32, (rows - 1) as f32) * PITCH + Vec2::splat(SIZE);
        let id = ui.next_auto_id();
        let (sections, mut response) =
            visibility::Sections::allocate(ui, id, size, self.preview, self.alpha);
        let palette = Palette::of(ui);
        let mut selected = *self.selected.packed;
        let start = sections.origin;
        let memory = response.id.with("swatch_color");
        let original = self.selected.base(ui.data(|d| d.get_temp(memory)));
        let mut base = original;
        let mut items = Vec::with_capacity(self.colors.len());
        for (i, &color) in self.colors.iter().enumerate() {
            let offset = vec2((i % columns) as f32, (i / columns) as f32) * PITCH;
            let swatch = Rect::from_min_size(start + offset, Vec2::splat(SIZE));
            let item = ui.interact(swatch, response.id.with(i), Sense::click());
            if item.clicked() {
                base = with_alpha(color, 255);
                selected = with_alpha(base, selected.a());
            }
            items.push(item);
        }
        let selection = self
            .colors
            .iter()
            .position(|&c| with_alpha(c, 255) == base)
            .or_else(|| {
                self.colors
                    .iter()
                    .position(|&c| selected.a() > 0 && with_alpha(c, selected.a()) == selected)
            });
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
        ui.data_mut(|d| d.insert_temp(memory, base));
        sections.draw(
            ui,
            &mut response,
            base,
            &mut selected,
            SliderHapticEffect::default(),
            extension,
        );
        self.selected
            .finish(&mut response, selected, base, base != original);
        response
    }
}

/// By default, the compact HSV field and hue strip. [`Self::color_space`]
/// switches to Miuix's channel sliders. Arrow keys move the focused cursor.
/// Hue and saturation survive passing through gray or black, independently per picker.
#[must_use = "add the color picker to a Ui"]
pub struct ColorPicker<'a> {
    color: ColorBinding<'a>,
    width: Option<f32>,
    space: Option<ColorSpace>,
    preview: bool,
    alpha: bool,
    haptic_effect: SliderHapticEffect,
}

impl<'a> ColorPicker<'a> {
    pub fn new(color: &'a mut Color32) -> Self {
        Self {
            color: ColorBinding::new(color),
            width: None,
            space: None,
            preview: true,
            alpha: true,
            haptic_effect: SliderHapticEffect::default(),
        }
    }

    /// Keep a second, opaque copy of the RGB channels to edit transparent colors.
    /// Initialize it with the same RGB as the main color, at full opacity.
    /// The main color supplies alpha and takes precedence if the two disagree.
    /// Edits update both bindings and report a change even when the packed
    /// color stays transparent. External updates should set both bindings.
    pub fn straight_rgb(mut self, rgb: &'a mut Color32) -> Self {
        self.color.rgb = Some(rgb);
        self
    }

    /// Override the available width. At least 52 points are reserved for the hue strip.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Show a 26-point slider per channel, plus preview and alpha by default.
    pub fn color_space(mut self, space: ColorSpace) -> Self {
        self.space = Some(space);
        self
    }

    /// Select the channel layout and set pointer feedback on all its tracks.
    /// Defaults to [`SliderHapticEffect::Edge`].
    pub fn haptic_effect(mut self, effect: SliderHapticEffect) -> Self {
        self.space.get_or_insert_default();
        self.haptic_effect = effect;
        self
    }

    /// Select the channel layout and reveal its color preview from the top.
    pub fn show_preview(mut self, enabled: bool) -> Self {
        self.space.get_or_insert_default();
        self.preview = enabled;
        self
    }

    /// Select the channel layout and reveal its alpha slider from the bottom.
    /// Hiding the slider leaves the selected color's opacity intact.
    pub fn show_alpha(mut self, enabled: bool) -> Self {
        self.space.get_or_insert_default();
        self.alpha = enabled;
        self
    }
}

#[derive(Clone, Copy)]
struct Selection {
    rgb: Color32,
    hsv: Hsv,
}

impl Selection {
    fn read(color: Color32, previous: Option<Self>) -> Self {
        if let Some(saved) = previous
            && saved.rgb == color
        {
            return saved;
        }
        let mut hsv = Hsv::from(color);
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

fn ring(ui: &Ui, center: Pos2) {
    ui.painter().circle_stroke(
        center,
        7.0,
        Stroke::new(8.0_f32, Color32::from_black_alpha(45)),
    );
    ui.painter()
        .circle_stroke(center, 7.0, Stroke::new(6.0_f32, Color32::WHITE));
}

fn edit(ui: &Ui, part: &Response, hsv: &mut Hsv, hue: bool) {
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
            hsv.h = 360. * ((point.x - rect.left() - 13.0) / (rect.width() - 26.0)).clamp(0.0, 1.0);
        } else {
            hsv.s = 100. * ((point.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            hsv.v = 100. * ((rect.bottom() - point.y) / rect.height()).clamp(0.0, 1.0);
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
                hsv.h = (hsv.h + dx * 360.).clamp(0.0, 360.);
            } else {
                hsv.s = (hsv.s + dx * 100.).clamp(0.0, 100.);
                hsv.v = (hsv.v + delta(Key::ArrowUp, Key::ArrowDown) * 100.).clamp(0.0, 100.);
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

#[derive(Default)]
struct SvFields {
    // Keep a short history for interleaved pickers scrolling together.
    // Weak references let the frame cache release hidden fields immediately.
    recent: [(Vec2, f32, Weak<Mesh>); 4],
}

impl SvFields {
    fn source(&self, size: Vec2, hue: f32) -> Option<Arc<Mesh>> {
        self.recent
            .iter()
            .filter(|(old_size, old_hue, _)| *old_size == size && *old_hue == hue)
            .find_map(|(_, _, mesh)| mesh.upgrade())
    }
}

impl egui::cache::ComputerMut<[u32; 5], Arc<Mesh>> for SvFields {
    fn compute(&mut self, key: [u32; 5]) -> Arc<Mesh> {
        let [left, top, right, bottom, hue] = key.map(f32::from_bits);
        let rect = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
        let source = self.source(rect.size(), hue);
        let mesh = Arc::new(field_mesh(rect, hue, source.as_deref()));
        self.recent.rotate_right(1);
        self.recent[0] = (rect.size(), hue, Arc::downgrade(&mesh));
        mesh
    }
}

fn field(ui: &Ui, rect: Rect, hue: f32) {
    // Dragging the SV ring leaves the field unchanged. Vertices are in
    // absolute points, so scrolling must invalidate even a same-size field.
    let key = [rect.left(), rect.top(), rect.right(), rect.bottom(), hue].map(f32::to_bits);
    let mesh = crate::presented::get::<Arc<Mesh>, SvFields, _>(ui.ctx(), key);
    ui.painter().add(egui::Shape::Mesh(mesh));
}

// A single pair of triangles would interpolate the two diagonals differently.
// Sample the bilinear SV field in small quads and round the four corners.
fn field_mesh(rect: Rect, hue: f32, source: Option<&Mesh>) -> Mesh {
    let mut mesh = Mesh::default();
    const COLS: u32 = 16;
    const ROWS: u32 = 24;
    mesh.reserve_vertices(((COLS + 1) * (ROWS + 1)) as usize);
    mesh.reserve_triangles((2 * COLS * ROWS) as usize);
    let radius = 14.0_f32;
    for row in 0..=ROWS {
        let t = row as f32 / ROWS as f32;
        let y = (1.0 - (t * std::f32::consts::PI).cos()) * 0.5;
        let dy = (radius - rect.height() * y.min(1.0 - y)).max(0.0);
        let inset = radius - (radius * radius - dy * dy).sqrt();
        for col in 0..=COLS {
            let x = inset + (rect.width() - 2.0 * inset) * col as f32 / COLS as f32;
            // Recompute absolute positions directly. Translating old positions
            // by a delta would accumulate rounding at fractional offsets.
            let color = match source {
                Some(old) => old.vertices[mesh.vertices.len()].color,
                None => Hsv::new(hue, 100. * x / rect.width(), 100. * (1.0 - y)).to_color(),
            };
            mesh.colored_vertex(rect.min + vec2(x, rect.height() * y), color);
            if source.is_none() && row > 0 && col > 0 {
                let bottom = row * (COLS + 1) + col;
                let top = bottom - COLS - 1;
                mesh.add_triangle(top - 1, top, bottom);
                mesh.add_triangle(top - 1, bottom, bottom - 1);
            }
        }
    }
    if let Some(old) = source {
        mesh.indices.extend_from_slice(&old.indices);
    }
    mesh
}

fn strip(ui: &Ui, rect: Rect) {
    crate::Squircle::of(ui).fill(ui.painter(), rect, 13.0, Color32::RED);
    let mut mesh = Mesh::default();
    for i in 0..=6 {
        let t = i as f32 / 6.0;
        let x = rect.left() + 13.0 + (rect.width() - 26.0) * t;
        let color = Hsv::new(t * 360., 100., 100.).to_color();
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

fn picker_width(ui: &Ui, requested: Option<f32>) -> f32 {
    let width = requested.unwrap_or(ui.available_width());
    if width.is_finite() {
        width.max(52.0)
    } else {
        260.0
    }
}

impl Widget for ColorPicker<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = picker_width(ui, self.width);
        if let Some(space) = self.space {
            return sliders::show(
                ui,
                self.color,
                width,
                space,
                self.preview,
                self.alpha,
                self.haptic_effect,
            );
        }
        let height = (width * 0.6).clamp(96.0, 180.0);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, height + 38.0), Sense::hover());
        let id = response.id.with("hsv");
        let previous = ui.data(|d| d.get_temp::<Selection>(id));
        let base = self.color.base(previous.map(|s| s.rgb));
        let mut state = Selection::read(base, previous);
        let before = state.hsv;
        let area = Rect::from_min_size(rect.min, vec2(width, height));
        let bar = Rect::from_min_size(rect.left_bottom() - vec2(0.0, 26.0), vec2(width, 26.0));
        let sv = ui.interact(area, id.with("sv"), Sense::click_and_drag());
        let hue = ui.interact(bar, id.with("hue"), Sense::click_and_drag());
        edit(ui, &sv, &mut state.hsv, false);
        edit(ui, &hue, &mut state.hsv, true);
        if before != state.hsv {
            state.rgb = state.hsv.to_color();
            let color = with_alpha(state.rgb, self.color.packed.a());
            self.color
                .finish(&mut response, color, state.rgb, base != state.rgb);
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        let hsv = state.hsv;
        sv.widget_info(|| {
            WidgetInfo::labeled(WidgetType::ColorButton, sv.enabled(), "Saturation / value")
        });
        hue.widget_info(|| WidgetInfo::slider(hue.enabled(), f64::from(hsv.h), "Hue"));
        if ui.is_rect_visible(area) {
            field(ui, area, hsv.h);
            let center = area.min + vec2(width * hsv.s / 100., height * (1.0 - hsv.v / 100.));
            ring(ui, area.shrink(11.0).clamp(center));
        }
        if ui.is_rect_visible(bar) {
            strip(ui, bar);
            ring(
                ui,
                pos2(
                    bar.left() + 13.0 + (width - 26.0) * hsv.h / 360.,
                    bar.center().y,
                ),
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
    fn sv_field_reuses_mesh_until_hue_or_bounds_change_and_evicts_when_hidden() {
        let ctx = Context::default();
        let draw = |mut color: Color32, width, offset| {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(offset);
                    ui.add(ColorPicker::new(&mut color).width(width));
                });
            });
            out.shapes
                .into_iter()
                .find_map(|entry| match entry.shape {
                    egui::Shape::Mesh(mesh) if mesh.vertices.len() == 17 * 25 => Some(mesh),
                    _ => None,
                })
                .expect("SV field")
        };
        let red = draw(Color32::RED, 200., 0.);
        assert_eq!(red.indices.len(), 16 * 24 * 6);
        let darker = draw(Color32::from_rgb(128, 64, 64), 200., 0.);
        assert!(Arc::ptr_eq(&red, &darker));
        let blue = draw(Color32::BLUE, 200., 0.);
        assert_ne!(red.vertices[16].color, blue.vertices[16].color);
        let moved = draw(Color32::BLUE, 200., 9.);
        assert!(moved.vertices[0].pos.y > blue.vertices[0].pos.y);
        let wider = draw(Color32::BLUE, 240., 9.);
        assert!(wider.vertices[16].pos.x > moved.vertices[16].pos.x);
        let saved = Arc::downgrade(&wider);
        drop(wider);
        assert!(saved.upgrade().is_some());
        let _ = ctx.run(Default::default(), |_| {});
        assert!(saved.upgrade().is_none());
    }

    #[test]
    fn translated_sv_samples_match_fresh_meshes_without_owning_the_source() {
        use egui::cache::ComputerMut;
        let mut fields = SvFields::default();
        let size = vec2(209.75, 125.5);
        let hue = 227.25;
        let mut previous = None;
        for n in 0..32 {
            let rect = Rect::from_min_size(pos2(7.625, n as f32 * 0.375), size);
            if let Some(ref last) = previous {
                assert!(Arc::ptr_eq(last, &fields.source(size, hue).unwrap()));
                assert!(fields.source(size, hue + 1.).is_none());
                assert!(fields.source(size + vec2(0., 0.25), hue).is_none());
            }
            let key = [rect.left(), rect.top(), rect.right(), rect.bottom(), hue].map(f32::to_bits);
            let actual = fields.compute(key);
            assert_eq!(*actual, field_mesh(rect, hue, None));
            previous = Some(actual);
        }
        drop(previous);
        assert!(fields.source(size, hue).is_none());
    }

    #[test]
    fn scrolling_interleaved_sv_fields_reuse_their_own_samples() {
        use egui::cache::ComputerMut;
        let mut fields = SvFields::default();
        let size = vec2(200., 120.);
        let mut previous = [None, None];
        for n in 0..8 {
            for (i, hue) in [12., 212.].into_iter().enumerate() {
                if let Some(last) = &previous[i] {
                    assert!(Arc::ptr_eq(last, &fields.source(size, hue).unwrap()));
                }
                let top = i as f32 * 160. + n as f32 * 0.375;
                let rect = Rect::from_min_size(pos2(8., top), size);
                let key =
                    [rect.left(), rect.top(), rect.right(), rect.bottom(), hue].map(f32::to_bits);
                let mesh = fields.compute(key);
                assert_eq!(*mesh, field_mesh(rect, hue, None));
                previous[i] = Some(mesh);
            }
        }
    }

    #[test]
    fn clipped_picker_skips_the_hidden_field_or_hue_strip() {
        let ctx = Context::default();
        let meshes = |top| {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let origin = ui.next_widget_position() + vec2(0., top);
                    ui.set_clip_rect(Rect::from_min_size(origin, vec2(200., 6.)));
                    let mut color = Color32::RED;
                    ui.add(ColorPicker::new(&mut color).width(200.));
                });
            });
            out.shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    egui::Shape::Mesh(mesh) => Some(mesh.vertices.len()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // At this width the field ends at 120 and the strip starts at 132.
        assert_eq!(meshes(50.), [17 * 25]);
        assert!(meshes(123.).is_empty());
        assert_eq!(meshes(140.), [14]);
    }

    #[test]
    fn sv_fields_follow_visible_bounds_across_widget_ids_and_drop_with_the_context() {
        let ctx = Context::default();
        let mut previous: Vec<Weak<Mesh>> = Vec::new();
        for generation in 0..16 {
            let out = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.push_id(generation, |ui| {
                        let mut color = Color32::RED;
                        ui.add(ColorPicker::new(&mut color).width(200.));
                        ui.add_space(generation as f32);
                        ui.add(ColorPicker::new(&mut color).width(200.));
                    });
                });
            });
            let meshes: Vec<_> = out
                .shapes
                .into_iter()
                .filter_map(|entry| match entry.shape {
                    egui::Shape::Mesh(mesh) if mesh.vertices.len() == 17 * 25 => Some(mesh),
                    _ => None,
                })
                .collect();
            assert_eq!(meshes.len(), 2);
            if generation > 0 {
                assert!(Weak::ptr_eq(&previous[0], &Arc::downgrade(&meshes[0])));
                assert!(previous[1].upgrade().is_none());
            }
            previous = meshes.iter().map(Arc::downgrade).collect();
        }
        assert!(previous.iter().all(|mesh| mesh.upgrade().is_some()));
        drop(ctx);
        assert!(previous.iter().all(|mesh| mesh.upgrade().is_none()));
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

    #[test]
    fn channel_layouts_do_not_emit_on_repaint_or_external_sync() {
        let ctx = Context::default();
        for color in [
            Color32::BLUE,
            Color32::from_rgba_unmultiplied(14, 93, 207, 83),
            Color32::BLACK,
            Color32::TRANSPARENT,
        ] {
            let mut edited = color;
            for space in ColorSpace::ALL {
                for _ in 0..3 {
                    let r = frame(&ctx, None, |ui| {
                        ui.add(ColorPicker::new(&mut edited).color_space(space).width(266.))
                    });
                    assert_eq!(r.rect.size(), vec2(266., 178.));
                    assert!(!r.changed());
                    assert_eq!(edited, color);
                }
            }
        }
    }

    #[test]
    fn channel_picks_are_idempotent_and_preserve_alpha() {
        use crate::color_space::{OkHsv, OkLab, OkLch};
        for (space, start, offset, expected) in [
            (
                ColorSpace::Hsv,
                Color32::RED,
                vec2(93., 13.),
                Hsv::new(120., 100., 100.).to_color(),
            ),
            (
                ColorSpace::OkHsv,
                Color32::BLUE,
                vec2(93., 13.),
                OkHsv::new(120., 100., 100.).to_color(),
            ),
            (
                ColorSpace::OkLab,
                Color32::BLACK,
                vec2(133., 13.),
                OkLab::new(50., 0., 0.).to_color(),
            ),
            (
                ColorSpace::OkLch,
                Color32::BLACK,
                vec2(133., 51.),
                OkLch::new(50., 0., 0.).to_color(),
            ),
        ] {
            let ctx = Context::default();
            let mut value = with_alpha(start, 197);
            let mut draw = |pos| {
                frame(&ctx, pos, |ui| {
                    ui.style_mut().animation_time = 0.;
                    ui.add(
                        ColorPicker::new(&mut value)
                            .width(266.)
                            .color_space(space)
                            .show_preview(false),
                    )
                })
            };
            let target = draw(None).rect.min + offset;
            assert!(draw(Some(target)).changed(), "{space:?}");
            assert!(!draw(Some(target)).changed());
            assert!(!draw(Some(target + vec2(6., 0.))).changed());
            assert!(!draw(None).changed());
            assert_eq!(value, with_alpha(expected, 197), "{space:?}");
        }
    }

    #[test]
    fn zero_alpha_keeps_straight_rgb_across_color_space_changes() {
        let ctx = Context::default();
        let original = Color32::from_rgb(33, 62, 220);
        let mut value = original;
        let mut draw = |space, pos| {
            let response = frame(&ctx, pos, |ui| {
                ui.add(ColorPicker::new(&mut value).width(266.).color_space(space))
            });
            (value, response)
        };
        let bottom = draw(ColorSpace::Hsv, None).1.rect.left_bottom();
        let clear = bottom + vec2(13., -13.);
        let opaque = bottom + vec2(253., -13.);
        assert_eq!(draw(ColorSpace::Hsv, Some(clear)).0, Color32::TRANSPARENT);
        assert!(!draw(ColorSpace::OkLch, None).1.changed());
        assert_eq!(draw(ColorSpace::OkLch, Some(opaque)).0, original);
    }

    #[test]
    fn transparent_channel_edits_reach_the_rgb_binding_across_models() {
        let ctx = Context::default();
        let mut color = Color32::TRANSPARENT;
        let mut rgb = Color32::RED;
        let mut draw = |space, pos, rgb: &mut Color32| {
            let hit = frame(&ctx, pos, |ui| {
                ui.style_mut().animation_time = 0.;
                ui.add(
                    ColorPicker::new(&mut color)
                        .straight_rgb(rgb)
                        .color_space(space)
                        .show_preview(false)
                        .width(266.),
                )
            });
            (color, hit)
        };
        let rect = draw(ColorSpace::Hsv, None, &mut rgb).1.rect;
        let green = rect.min + vec2(93., 13.);
        let (packed, hit) = draw(ColorSpace::Hsv, Some(green), &mut rgb);
        assert!(hit.changed());
        assert_eq!((packed, rgb), (Color32::TRANSPARENT, Color32::GREEN));
        assert!(!draw(ColorSpace::Hsv, Some(green), &mut rgb).1.changed());
        for space in ColorSpace::ALL {
            assert!(!draw(space, None, &mut rgb).1.changed());
            assert_eq!(rgb, Color32::GREEN);
        }

        // A controlled update to RGB alone must also override cached channels.
        rgb = Color32::from_rgb(33, 62, 220);
        assert!(!draw(ColorSpace::OkLch, None, &mut rgb).1.changed());
        let opaque = rect.right_bottom() - vec2(13., 13.);
        let (packed, hit) = draw(ColorSpace::OkLch, Some(opaque), &mut rgb);
        assert!(hit.changed());
        assert_eq!(packed, Color32::from_rgb(33, 62, 220));
    }

    #[test]
    fn straight_rgb_survives_low_alpha_and_respects_external_packed_updates() {
        for (rgb, packed, expected) in [
            (
                Color32::from_rgb(33, 62, 220),
                Color32::from_rgba_unmultiplied(33, 62, 220, 1),
                Color32::from_rgb(33, 62, 220),
            ),
            (
                Color32::BLUE,
                Color32::from_rgba_unmultiplied(255, 0, 0, 1),
                Color32::RED,
            ),
        ] {
            let ctx = Context::default();
            let (mut straight, mut color) = (rgb, packed);
            let mut draw = |pos| {
                let hit = frame(&ctx, pos, |ui| {
                    ui.add(
                        ColorPicker::new(&mut color)
                            .straight_rgb(&mut straight)
                            .color_space(ColorSpace::OkLab)
                            .width(266.),
                    )
                });
                (straight, color, hit)
            };
            let (initial, input, rect) = draw(None);
            assert_eq!((initial, input, rect.changed()), (rgb, packed, false));
            let (base, output, hit) = draw(Some(rect.rect.right_bottom() - vec2(13., 13.)));
            assert_eq!((base, output, hit.changed()), (expected, expected, true));
        }
    }

    #[test]
    fn compact_picker_and_presets_share_the_transparent_binding() {
        let ctx = Context::default();
        let mut color = Color32::TRANSPARENT;
        let mut rgb = Color32::RED;
        let mut draw = |presets, pos| {
            let hit = frame(&ctx, pos, |ui| {
                if presets {
                    ui.add(
                        ColorPalette::new(&mut color, &[Color32::GREEN, Color32::BLUE])
                            .straight_rgb(&mut rgb),
                    )
                } else {
                    ui.add(
                        ColorPicker::new(&mut color)
                            .straight_rgb(&mut rgb)
                            .width(266.),
                    )
                }
            });
            (color, rgb, hit)
        };
        let green = draw(false, None).2.rect.left_bottom() + vec2(93., -13.);
        let (packed, base, hit) = draw(false, Some(green));
        assert_eq!(
            (packed, base, hit.changed()),
            (Color32::TRANSPARENT, Color32::GREEN, true)
        );
        let blue = draw(true, None).2.rect.right_center() - vec2(16., 0.);
        let (packed, base, hit) = draw(true, Some(blue));
        assert_eq!(
            (packed, base, hit.changed()),
            (Color32::TRANSPARENT, Color32::BLUE, true)
        );
    }

    #[test]
    fn transparent_grid_edits_survive_rebuilding_swatches() {
        for bound in [false, true] {
            let ctx = Context::default();
            let mut color = Color32::TRANSPARENT;
            let mut rgb = Color32::BLUE;
            let mut draw = |gray, pos| {
                let hit = frame(&ctx, pos, |ui| {
                    ui.style_mut().animation_time = 0.;
                    let grid = ColorPalette::grid(&mut color)
                        .include_gray_column(gray)
                        .show_preview(false)
                        .width(260.);
                    ui.add(if bound {
                        grid.straight_rgb(&mut rgb)
                    } else {
                        grid
                    })
                });
                (color, rgb, hit)
            };
            let green = Color32::from_rgb(0, 187, 0);
            let cell = draw(true, None).2.rect.min + vec2(90., 70.);
            let (packed, straight, hit) = draw(true, Some(cell));
            assert_eq!(hit.changed(), bound);
            assert_eq!(packed, Color32::TRANSPARENT);
            if bound {
                assert_eq!(straight, green);
            }
            assert!(!draw(true, Some(cell)).2.changed());
            let resized = draw(false, None).2;
            assert!(!resized.changed());
            let opaque = resized.rect.right_bottom() - vec2(13., 13.);
            assert_eq!(draw(false, Some(opaque)).0, green);
        }
    }

    #[test]
    fn external_neutrals_replace_hsv_and_ok_lch_channels() {
        use crate::OkLch;
        for space in [ColorSpace::Hsv, ColorSpace::OkLch] {
            let ctx = Context::default();
            let draw = |color: &mut Color32, pos| {
                frame(&ctx, pos, |ui| {
                    ui.style_mut().animation_time = 0.;
                    ui.add(
                        ColorPicker::new(color)
                            .color_space(space)
                            .width(266.)
                            .show_preview(false),
                    )
                })
            };
            let mut color = Color32::BLUE;
            let target = draw(&mut color, None).rect.min + vec2(133., 89.);
            color = Color32::BLACK;
            assert!(!draw(&mut color, None).changed());
            if space == ColorSpace::OkLch {
                let lightness = target - vec2(0., 38.);
                assert!(draw(&mut color, Some(lightness)).changed());
                assert_eq!(color, Color32::from_gray(32));
            }
            assert!(draw(&mut color, Some(target)).changed());
            let expected = if space == ColorSpace::Hsv {
                Color32::from_gray(128)
            } else {
                OkLch::new(50., 50., 0.).to_color()
            };
            assert_eq!(color, expected, "{space:?}");
        }
    }

    #[test]
    fn generated_palette_drags_and_keeps_selection_when_transparent() {
        let ctx = Context::default();
        let mut color = Color32::from_black_alpha(122);
        let mut draw = |events| {
            let mut changed = false;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let r = ui.add(
                                ColorPalette::grid(&mut color)
                                    .width(260.)
                                    .show_preview(false),
                            );
                            assert_eq!(r.rect.size(), vec2(260., 178.));
                            changed |= r.changed();
                        });
                },
            );
            (color, changed)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let start = pos2(10., 70.);
        let end = pos2(90., 70.);
        let red = Color32::from_rgb(187, 0, 0);
        let green = Color32::from_rgb(0, 187, 0);
        draw(vec![]);
        assert_eq!(
            draw(vec![Event::PointerMoved(start), button(start, true)]),
            (with_alpha(red, 122), true)
        );
        assert_eq!(
            draw(vec![Event::PointerMoved(end)]),
            (with_alpha(green, 122), true)
        );
        assert_eq!(
            draw(vec![button(end, false)]),
            (with_alpha(green, 122), false)
        );
        let click = |pos| {
            vec![
                Event::PointerMoved(pos),
                button(pos, true),
                button(pos, false),
            ]
        };
        assert_eq!(draw(click(pos2(13., 165.))), (Color32::TRANSPARENT, true));
        assert_eq!(draw(click(start)), (Color32::TRANSPARENT, false));
        assert_eq!(draw(click(pos2(247., 165.))), (red, true));
        assert_eq!(draw(click(start)), (red, false));
    }

    #[test]
    fn a_stationary_channel_drag_and_release_leave_controlled_updates_intact() {
        let ctx = Context::default();
        let mut value = Color32::RED;
        let mut step = |events, external: Option<Color32>| {
            if let Some(next) = external {
                value = next;
            }
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.add(ColorPicker::new(&mut value).width(266.).show_preview(false));
                        });
                },
            );
            value
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let red = pos2(13., 13.);
        let green = pos2(93., 13.);
        step(vec![], None);
        step(vec![Event::PointerMoved(red), button(red, true)], None);
        assert_eq!(step(vec![Event::PointerMoved(green)], None), Color32::GREEN);
        assert_eq!(step(vec![], Some(Color32::BLUE)), Color32::BLUE);
        assert_eq!(step(vec![button(green, false)], None), Color32::BLUE);
    }

    #[test]
    fn disabled_channels_and_generated_palette_are_read_only() {
        for grid in [false, true] {
            let ctx = Context::default();
            let mut color = Color32::BLUE;
            let mut draw = |pos| {
                frame(&ctx, pos, |ui| {
                    if grid {
                        ui.add_enabled(false, ColorPalette::grid(&mut color).width(260.))
                    } else {
                        ui.add_enabled(
                            false,
                            ColorPicker::new(&mut color)
                                .width(260.)
                                .color_space(ColorSpace::OkLab),
                        )
                    }
                })
            };
            let rect = draw(None).rect;
            for y in [51., 89., rect.height() - 13.] {
                assert!(!draw(Some(rect.min + vec2(45., y))).changed());
            }
            assert_eq!(color, Color32::BLUE);
        }
    }

    #[test]
    fn hue_and_saturation_set_while_black_survive_keyboard_and_drag_edits() {
        let ctx = Context::default();
        let mut color = Color32::from_black_alpha(132);
        let mut draw = |events| {
            let mut changed = false;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let r = ui.add(
                                ColorPicker::new(&mut color)
                                    .color_space(ColorSpace::Hsv)
                                    .show_preview(false)
                                    .show_alpha(false)
                                    .width(266.),
                            );
                            assert_eq!(r.rect.height(), 102.);
                            changed |= r.changed();
                        });
                },
            );
            (color, changed)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let click = |pos| {
            vec![
                Event::PointerMoved(pos),
                button(pos, true),
                button(pos, false),
            ]
        };
        draw(vec![]);
        assert!(!draw(click(pos2(93., 13.))).1);
        assert!(!draw(click(pos2(253., 51.))).1);
        let black = pos2(13., 89.);
        assert!(!draw(click(black)).1);
        let end = Event::Key {
            key: Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let green = Color32::from_rgba_unmultiplied(0, 255, 0, 132);
        assert_eq!(draw(vec![end]), (green, true));
        let full = pos2(253., 89.);
        draw(vec![Event::PointerMoved(full), button(full, true)]);
        assert_eq!(
            draw(vec![Event::PointerMoved(black)]),
            (Color32::from_black_alpha(132), true)
        );
        assert!(!draw(vec![button(black, false)]).1);
        assert_eq!(draw(click(full)), (green, true));
    }
}
