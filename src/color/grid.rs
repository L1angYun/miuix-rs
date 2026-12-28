// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/ColorPalette.kt.

use super::{Hsv, sliders, with_alpha};
use crate::Palette;
use egui::{
    Color32, ColorImage, CursorIcon, EventFilter, Key, PointerButton, Rect, Response, Sense,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub rows: usize,
    pub hues: usize,
    pub gray: bool,
    pub radius: f32,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            rows: 7,
            hues: 12,
            gray: true,
            radius: 16.,
        }
    }
}

#[derive(Clone)]
struct GridState {
    dimensions: (usize, usize, bool),
    colors: Arc<[Color32]>,
    texture: TextureHandle,
    selected: usize,
    last: Color32,
}

impl Grid {
    fn columns(self) -> usize {
        self.hues + usize::from(self.gray)
    }

    fn swatches(self) -> Vec<Color32> {
        let value = if self.rows == 1 { 100. } else { 220. / 3. };
        let middle = self.rows / 2;
        let base: Vec<_> = (0..self.hues)
            .map(|i| Hsv::new(360. * i as f32 / self.hues as f32, 100., value).to_color())
            .collect();
        let mut colors = Vec::with_capacity(self.rows * self.columns());
        for row in 0..self.rows {
            if row == middle {
                colors.extend_from_slice(&base);
            } else {
                let (end, t) = if row < middle {
                    (Color32::WHITE, 0.75 * (middle - row) as f32 / middle as f32)
                } else {
                    (
                        Color32::BLACK,
                        0.60 * (row - middle) as f32 / (self.rows - 1 - middle) as f32,
                    )
                };
                colors.extend(base.iter().map(|color| color.lerp_to_gamma(end, t)));
            }
            if self.gray {
                let value = 1. - row as f32 / (self.rows - 1).max(1) as f32;
                colors.push(Hsv::new(0., 0., value * 100.).to_color());
            }
        }
        colors
    }

    fn nearest(self, color: Color32, colors: &[Color32]) -> usize {
        let color = with_alpha(color, 255);
        let gray = self.gray && Hsv::from(color).s < 5.;
        let distance = |c: Color32| {
            let sq = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
            sq(c.r(), color.r()) + sq(c.g(), color.g()) + sq(c.b(), color.b())
        };
        colors
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.gray || (*i % self.columns() == self.hues) == gray)
            .min_by_key(|(_, c)| distance(**c))
            .map_or(0, |(i, _)| i)
    }

    pub fn show(
        self,
        ui: &mut Ui,
        color: &mut Color32,
        width: Option<f32>,
        preview: bool,
        alpha: bool,
    ) -> Response {
        let cols = self.columns();
        let ratio = cols as f32 / self.rows as f32;
        let width = width.unwrap_or(ui.available_width());
        let width = (if width.is_finite() {
            width
        } else {
            180. * ratio
        })
        .max(52.);
        let density = ui.pixels_per_point();
        let width_px = (width * density).round().max(1.);
        let pixels = [
            width_px,
            (width_px / ratio)
                .round()
                .min((180. * density).round())
                .max(1.),
        ];
        let size = vec2(pixels[0], pixels[1]) / density;
        let pitch = sliders::pitch(ui);
        let extra = pitch * (f32::from(preview) + f32::from(alpha));
        let (rect, mut response) = ui.allocate_exact_size(size + vec2(0., extra), Sense::hover());
        let origin = rect.min + vec2(0., pitch * f32::from(preview));
        let area = Rect::from_min_size(
            pos2(
                (origin.x * density).round() / density,
                (origin.y * density).round() / density,
            ),
            size,
        );
        let id = response.id.with("miuix_palette");
        let dimensions = (self.rows, self.hues, self.gray);
        let old = *color;
        let mut state = ui
            .data(|d| d.get_temp::<GridState>(id))
            .filter(|s| s.dimensions == dimensions)
            .unwrap_or_else(|| {
                let colors = self.swatches();
                // One texel per cell and a single antialiased contour. This
                // keeps the interior seam-free at fractional zoom factors.
                let image = ColorImage::new([cols, self.rows], colors.clone());
                let texture =
                    ui.ctx()
                        .load_texture("Miuix palette", image, TextureOptions::NEAREST);
                let selected = self.nearest(old, &colors);
                GridState {
                    dimensions,
                    colors: colors.into(),
                    texture,
                    selected,
                    last: old,
                }
            });
        if state.last != old && with_alpha(state.colors[state.selected], old.a()) != old {
            state.selected = self.nearest(old, &state.colors);
        }
        let rtl = ui.layout().prefer_right_to_left();
        let mirror = |column: usize| if rtl { cols - 1 - column } else { column };
        let grid = ui
            .interact(area, id.with("grid"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        let mut index = state.selected;
        let mut pick = false;
        if grid.enabled() {
            if (grid.clicked_by(PointerButton::Primary)
                || grid.dragged_by(PointerButton::Primary)
                || grid.drag_stopped_by(PointerButton::Primary)
                || (grid.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down())))
                && let Some(pos) = grid.interact_pointer_pos()
            {
                grid.request_focus();
                let p = (pos - area.min) * density;
                let column = cell_at(p.x, pixels[0], cols);
                let row = cell_at(p.y, pixels[1], self.rows);
                index = row * cols + mirror(column);
                pick = true;
            }
            if grid.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        grid.id,
                        EventFilter {
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            ..Default::default()
                        },
                    )
                });
                ui.input(|input| {
                    let step = |plus, minus| {
                        input.num_presses(plus) as isize - input.num_presses(minus) as isize
                    };
                    let dx = step(Key::ArrowRight, Key::ArrowLeft);
                    let dy = step(Key::ArrowDown, Key::ArrowUp);
                    if dx != 0 || dy != 0 {
                        let x = mirror(index % cols).saturating_add_signed(dx).min(cols - 1);
                        let y = (index / cols).saturating_add_signed(dy).min(self.rows - 1);
                        index = y * cols + mirror(x);
                        pick = true;
                    }
                    if input.key_pressed(Key::Home) {
                        index = 0;
                        pick = true;
                    } else if input.key_pressed(Key::End) {
                        index = state.colors.len() - 1;
                        pick = true;
                    }
                    pick |= input.key_pressed(Key::Enter) || input.key_pressed(Key::Space);
                });
            }
        }
        state.selected = index;
        let base = state.colors[index];
        if pick {
            *color = with_alpha(base, old.a());
        }
        grid.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::ColorButton,
                grid.enabled(),
                format!(
                    "Color palette, row {}, column {}",
                    index / cols + 1,
                    index % cols + 1
                ),
            )
        });
        if ui.is_rect_visible(area) {
            let bias = vec2(sample_bias(cols), sample_bias(self.rows));
            sliders::texture(ui, area, self.radius, &state.texture, |p| {
                let uv = ((p - area.min) * density + bias) / vec2(pixels[0], pixels[1]);
                pos2(if rtl { 1. - uv.x } else { uv.x }, uv.y)
            });
            let cell = |i: usize, extent: f32, count: usize| {
                let edge = |n: usize| (extent * n as f32 / count as f32).floor() / density;
                let (lo, hi) = (edge(i), edge(i + 1));
                ((lo + hi) * 0.5, hi - lo)
            };
            let (x, w) = cell(mirror(index % cols), pixels[0], cols);
            let (y, h) = cell(index / cols, pixels[1], self.rows);
            sliders::indicator(ui, area.min + vec2(x, y), w.min(h));
            if grid.has_focus() {
                ui.painter().rect_stroke(
                    area.expand(2.),
                    self.radius as u8,
                    Stroke::new(1.5_f32, Palette::of(ui).primary),
                    StrokeKind::Outside,
                );
            }
        }
        response |= grid;
        if alpha {
            response |=
                sliders::alpha_slider(ui, id.with("alpha"), sliders::bottom(rect), base, color);
        }
        if preview {
            sliders::preview(ui, rect, *color);
        }
        state.last = *color;
        ui.data_mut(|d| d.insert_temp(id, state));
        if old != *color {
            response.mark_changed();
        }
        response
    }
}

// The nearest sampler floors (pixel + 0.5 + bias) * count / extent.
// Center the sample between adjacent integer boundaries of cell_at, so an
// exactly divisible edge cannot drift to its neighbor during interpolation.
fn sample_bias(count: usize) -> f32 {
    0.5 - 0.5 / count as f32
}

fn cell_at(position: f32, extent: f32, count: usize) -> usize {
    let pixel = position.floor().clamp(0., extent - 1.) as usize;
    ((pixel + 1) * count - 1) / extent as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_match_the_center_row_and_gray_column() {
        let grid = Grid::default();
        let colors = grid.swatches();
        assert_eq!(colors.len(), 91);
        assert_eq!(colors[12], Color32::WHITE);
        assert_eq!(colors[25], Color32::from_gray(212));
        assert_eq!(colors[39], Color32::from_rgb(187, 0, 0));
        assert_eq!(colors[90], Color32::BLACK);
        assert_eq!(grid.nearest(Color32::from_gray(125), &colors), 51);
        let one = Grid {
            rows: 1,
            hues: 3,
            ..grid
        }
        .swatches();
        assert_eq!(
            one,
            [
                Color32::RED,
                Color32::from_rgb(0, 255, 0),
                Color32::BLUE,
                Color32::WHITE
            ]
        );
    }

    #[test]
    fn nearest_texture_sampling_matches_hits_in_both_directions() {
        for count in [1, 3, 7, 12, 13, 18, 256, 361] {
            for extent in [21, 180, 315, 397, 622, 2048] {
                let width = extent as f32;
                for x in 0..extent {
                    let center = x as f32 + 0.5;
                    let expected = cell_at(center, width, count);
                    let uv = (center + sample_bias(count)) / width;
                    assert_eq!((uv * count as f32) as usize, expected);
                    assert_eq!(((1. - uv) * count as f32) as usize, count - 1 - expected);
                }
            }
        }
    }

    #[test]
    fn hit_testing_inverts_pixel_edges() {
        for width in 13..=397 {
            for col in 0..13 {
                let left = col * width / 13;
                let right = (col + 1) * width / 13;
                for x in [left, right - 1] {
                    assert_eq!(cell_at(x as f32, width as f32, 13), col);
                }
            }
        }
    }
}
