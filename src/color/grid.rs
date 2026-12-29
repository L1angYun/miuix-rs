// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/ColorPalette.kt.

use super::{Hsv, sliders, with_alpha};
use crate::Palette;
use egui::{
    Color32, ColorImage, CursorIcon, EventFilter, Key, PointerButton, Rect, Response, Sense,
    Stroke, StrokeKind, TextureOptions, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use std::sync::{Arc, OnceLock};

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

type Dimensions = (usize, usize, bool);

// Keyboard selection and the alpha track can still need the swatches when
// the grid scrolls off screen. Age its GPU texture independently.
type PaletteSlot = Arc<OnceLock<Vec<Color32>>>;

#[derive(Default)]
struct Palettes;

impl egui::cache::ComputerMut<Dimensions, PaletteSlot> for Palettes {
    fn compute(&mut self, _: Dimensions) -> PaletteSlot {
        PaletteSlot::default()
    }
}

#[derive(Clone, Copy)]
struct GridState {
    dimensions: Dimensions,
    selected: usize,
    last: Color32,
    press: Option<GridPress>,
}

#[derive(Clone, Copy)]
struct GridPress {
    frame: u64,
    rtl: bool,
    cell: usize,
}

// PaletteGrid selects on down and on transitions to another cell while
// pressed. A release can carry an unrelated coordinate, and a controlled
// picker may receive an external color while the pointer is stationary.
fn pointer_selection(
    grid: &Response,
    press: &mut Option<GridPress>,
    rtl: bool,
    cell: impl Fn(egui::Pos2) -> usize,
) -> Option<usize> {
    let mut held = press.take();
    let captured = grid.is_pointer_button_down_on() || grid.dragged_by(PointerButton::Primary);
    let acquired = captured || grid.clicked_by(PointerButton::Primary);
    if !grid.enabled() || (!acquired && held.is_none()) {
        return None;
    }
    let ctx = &grid.ctx;
    let frame = ctx.cumulative_frame_nr();
    held = held.filter(|p| p.rtl == rtl && frame.saturating_sub(p.frame) <= 1);
    let transform = ctx.layer_transform_from_global(grid.layer_id);
    let index_at = |pos| cell(transform.map_or(pos, |t| t * pos));
    ctx.input(|input| {
        if !input.focused
            || input.key_pressed(Key::Escape)
            || (!captured && !input.pointer.primary_released())
            || input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::WindowFocused(false)
                        | egui::Event::Touch {
                            phase: egui::TouchPhase::Cancel,
                            ..
                        }
                )
            })
        {
            return None;
        }
        let mut selected = None;
        for event in &input.events {
            match event {
                egui::Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed,
                    pos,
                    ..
                } => {
                    held = (*pressed && acquired).then(|| {
                        let cell = index_at(*pos);
                        selected = Some(cell);
                        GridPress { frame, rtl, cell }
                    });
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(p) = &mut held {
                        let next = index_at(*pos);
                        if next != p.cell {
                            p.cell = next;
                            selected = Some(next);
                        }
                    }
                }
                _ => {}
            }
        }
        if captured && input.pointer.primary_down() {
            *press = held.map(|p| GridPress { frame, ..p });
        }
        selected
    })
}

impl Grid {
    fn columns(self) -> usize {
        self.hues + usize::from(self.gray)
    }

    fn swatches(self) -> Vec<Color32> {
        let value = if self.rows == 1 { 100. } else { 220. / 3. };
        let middle = self.rows / 2;
        let hue_step = 360. / self.hues as f32;
        let base: Vec<_> = (0..self.hues)
            .map(|i| Hsv::new((i as f32 * hue_step) % 360., 100., value).to_color())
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
        extension: f32,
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
        let slot = crate::presented::get::<PaletteSlot, Palettes, _>(ui.ctx(), dimensions);
        let colors = slot.get_or_init(|| self.swatches());
        let mut state = ui
            .data(|d| d.get_temp::<GridState>(id))
            .filter(|s| s.dimensions == dimensions)
            .unwrap_or_else(|| GridState {
                dimensions,
                selected: self.nearest(old, colors),
                last: old,
                press: None,
            });
        if state.last != old && with_alpha(colors[state.selected], old.a()) != old {
            state.selected = self.nearest(old, colors);
        }
        let rtl = crate::controls::reading_rtl(ui);
        let mirror = |column: usize| if rtl { cols - 1 - column } else { column };
        let grid = ui
            .interact(area, id.with("grid"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        let mut index = state.selected;
        let mut pick = false;
        let pointer = pointer_selection(&grid, &mut state.press, rtl, |pos| {
            let p = (pos - area.min) * density;
            let column = cell_at(p.x, pixels[0], cols);
            let row = cell_at(p.y, pixels[1], self.rows);
            row * cols + mirror(column)
        });
        if grid.enabled() {
            if let Some(next) = pointer {
                grid.request_focus();
                index = next;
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
                        index = colors.len() - 1;
                        pick = true;
                    }
                    pick |= input.key_pressed(Key::Enter) || input.key_pressed(Key::Space);
                });
            }
        }
        state.selected = index;
        let base = colors[index];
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
            // One texel per cell and a single antialiased contour. Upload
            // outside egui's memory lock and only for a visible grid.
            let upload = sliders::visible_texture(ui, sliders::ImageKey::Palette(dimensions));
            let texture = upload.get_or_init(|| {
                let image = ColorImage::new([cols, self.rows], colors.clone());
                ui.ctx()
                    .load_texture("Miuix palette", image, TextureOptions::NEAREST)
            });
            let bias = vec2(sample_bias(cols), sample_bias(self.rows));
            sliders::texture(ui, area, self.radius, extension, texture, |p| {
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
            response |= sliders::alpha_slider(
                ui,
                id.with("alpha"),
                sliders::bottom(rect),
                base,
                color,
                crate::controls::SliderHapticEffect::default(),
                extension,
            );
        }
        if preview {
            sliders::preview(ui, rect, *color, extension);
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
    use crate::ColorPalette;
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, RawInput, TextureId};

    fn draw(
        ctx: &Context,
        color: &mut Color32,
        events: Vec<Event>,
        count: usize,
    ) -> egui::FullOutput {
        ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    for _ in 0..count {
                        ui.add(ColorPalette::grid(color).width(260.).show_preview(false));
                    }
                });
            },
        )
    }

    #[test]
    fn switching_corners_only_updates_the_contours_not_the_textures_or_selection() {
        let ctx = Context::default();
        let mut color = Color32::BLUE;
        let mut render = |enabled| {
            let output = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let response = ui.add(
                        ColorPalette::grid(&mut color)
                            .width(260.)
                            .corner_radius(19.)
                            .squircle_enabled(enabled),
                    );
                    assert!(!response.changed());
                });
            });
            assert_eq!(color, Color32::BLUE);
            let extension = if enabled {
                crate::geometry::DEFAULT_EXTENSION
            } else {
                1.
            };
            let preview = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Path(path) if path.fill == Color32::BLUE => Some(path),
                    _ => None,
                })
                .unwrap();
            let rect = Rect::from_points(&preview.points);
            assert_eq!(
                preview.points,
                crate::geometry::squircle_points_with_extension(
                    rect,
                    rect.height() * 0.5,
                    extension
                )
            );
            let meshes = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                        Some(mesh)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(meshes.len(), 2);
            for (mesh, radius) in meshes.iter().zip([19., 13.]) {
                // The midpoint of each feather pair lies on the clip path.
                let tangent = (mesh.vertices[0].pos.x + mesh.vertices[1].pos.x) * 0.5;
                assert!((tangent - rect.left() - radius * extension).abs() < 1e-4);
            }
            [meshes[0].texture_id, meshes[1].texture_id]
        };
        let original = render(true);
        assert_eq!(render(false), original);
        assert_eq!(render(true), original);
    }

    #[test]
    fn identical_grids_share_uploads_until_the_last_picker_leaves() {
        let ctx = Context::default();
        let mut color = Color32::BLUE;
        let uploads = |output: egui::FullOutput| {
            output
                .textures_delta
                .set
                .into_iter()
                .map(|(id, _)| id)
                .filter(|&id| id != TextureId::Managed(0))
                .collect::<Vec<_>>()
        };
        let ids = uploads(draw(&ctx, &mut color, vec![], 2));
        assert_eq!(ids.len(), 2, "one palette and one checkerboard");
        assert!(uploads(draw(&ctx, &mut color, vec![], 1)).is_empty());
        let manager = ctx.tex_manager();
        assert!(ids.iter().all(|&id| manager.read().meta(id).is_some()));
        // Keep the widget mounted and clip its paint, as in a scrolled list.
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(Rect::NOTHING);
                ui.add(
                    ColorPalette::grid(&mut color)
                        .width(260.)
                        .show_preview(false),
                );
            });
        });
        assert!(ids.iter().all(|&id| manager.read().meta(id).is_none()));
    }

    #[test]
    fn only_pressed_cell_transitions_select_even_when_events_are_batched() {
        let ctx = Context::default();
        let mut color = Color32::BLUE;
        let red = Color32::from_rgb(187, 0, 0);
        let green = Color32::from_rgb(0, 187, 0);
        let a = pos2(10., 70.);
        let b = pos2(90., 70.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let mut step = |events, external: Option<Color32>| {
            if let Some(next) = external {
                color = next;
            }
            draw(&ctx, &mut color, events, 1);
            color
        };
        step(vec![], None);
        let down = || vec![Event::PointerMoved(a), button(a, true)];
        assert_eq!(step(down(), None), red);
        // A controlled update is not undone by idle frames or a small
        // movement inside the same cell. Releasing does not select again.
        assert_eq!(step(vec![], Some(green)), green);
        assert_eq!(
            step(vec![Event::PointerMoved(a + vec2(1., 0.))], None),
            green
        );
        assert_eq!(step(vec![button(a, false)], None), green);

        assert_eq!(step(down(), None), red);
        assert_eq!(
            step(vec![Event::PointerMoved(b), button(a, false)], None),
            green
        );

        assert_eq!(step(down(), None), red);
        step(
            vec![Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(2),
                phase: egui::TouchPhase::Cancel,
                pos: a,
                force: None,
            }],
            None,
        );
        assert_eq!(step(vec![Event::PointerMoved(b)], None), red);
        assert_eq!(step(vec![button(b, false)], None), red);
    }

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
