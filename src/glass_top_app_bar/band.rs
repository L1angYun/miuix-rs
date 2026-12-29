// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassTopAppBar.kt and TextureEffect.kt (Apache-2.0).

use super::*;
use egui::{Mesh, Pos2, cache::ComputerMut, epaint::Vertex};
use std::hash::{Hash, Hasher};

const SCRIM: [(f32, f32); 6] = [
    (0., 0.56),
    (0.25, 0.48),
    (0.5, 0.34),
    (0.75, 0.16),
    (0.9, 0.05),
    (1., 0.),
];

#[derive(Clone, Copy)]
pub(super) struct Band {
    pub rect: Rect,
    pub texture: Option<TextureId>,
    pub start: f32,
    screen: Rect,
    color: Color32,
    dedicated: bool,
    fade: f32,
}

impl GlassTopAppBar<'_> {
    pub(super) fn band(&self, ui: &Ui, rect: Rect, covered: f32, extra: f32) -> Band {
        let screen = ui.ctx().screen_rect();
        let texture = self
            .progressive_texture
            .or(self.backdrop)
            .filter(|_| self.progressive && screen.is_positive());
        let scale = ui.pixels_per_point();
        let overhang = self.overhang.round_to_pixels(scale);
        let height = if texture.is_some() {
            (covered + self.overhang.max(Self::PROGRESSIVE_BLUR_OVERHANG)).round_to_pixels(scale)
        } else {
            rect.height().round_to_pixels(scale) + overhang
        };
        Band {
            rect: Rect::from_min_size(rect.min, vec2(rect.width(), height)),
            texture,
            start: if texture.is_some() && height > 0. {
                (extra / height).clamp(0., 0.95)
            } else {
                0.
            },
            screen,
            // Palette.surface is the legacy surfaceVariant role.
            color: self
                .band_color
                .unwrap_or_else(|| Palette::of(ui).page_surface),
            dedicated: self.progressive_texture.is_some(),
            fade: 36. + overhang,
        }
    }
}

// Cache only stationary geometry. The capture and its live gradient start
// still run for every visible frame, even when the band has not moved.
impl Hash for Band {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for r in [self.rect, self.screen] {
            [r.left(), r.top(), r.right(), r.bottom()]
                .map(f32::to_bits)
                .hash(state);
        }
        self.color.hash(state);
        self.texture.hash(state);
        self.dedicated.hash(state);
        self.fade.to_bits().hash(state);
        self.start.to_bits().hash(state);
    }
}

#[derive(Default)]
pub(super) struct BandPainter;

pub(super) type BandCache = egui::cache::FrameCache<Shape, BandPainter>;

impl ComputerMut<Band, Shape> for BandPainter {
    fn compute(&mut self, band: Band) -> Shape {
        band.meshes(1., 1.)
    }
}

impl Band {
    pub(super) fn shape(self, ui: &Ui, opacity: f32) -> Shape {
        if opacity == 1. && ui.opacity() == 1. {
            ui.memory_mut(|m| m.caches.cache::<BandCache>().get(self))
        } else {
            self.meshes(opacity, ui.opacity())
        }
    }

    fn meshes(self, opacity: f32, parent: f32) -> Shape {
        let band = self.rect;
        let height = band.height();
        let mut mask = Mesh::default();
        let rows = if self.texture.is_some() {
            SCRIM.len()
        } else {
            18
        };
        reserve(&mut mask, rows);
        let mut stop = |distance: f32, alpha: f32| {
            strip(
                &mut mask,
                band,
                distance,
                self.color.gamma_multiply(alpha * opacity),
                None,
            );
        };
        let Some(texture) = self.texture else {
            // TopAppBarFixedFadeBrush starts inside the collapsed row.
            let start = (height - self.fade).max(0.);
            if start > 0. {
                stop(0., 0.9);
            }
            for i in 0..=16 {
                let t = i as f32 / 16.;
                let smoother = t * t * t * (t * (t * 6. - 15.) + 10.);
                stop(start + t * self.fade, 0.9 * (1. - smoother));
            }
            return Shape::mesh(mask);
        };
        for (t, a) in SCRIM {
            stop(t * height, a);
        }
        let mut image = Mesh::with_texture(texture);
        if self.dedicated && opacity == 1. && parent == 1. {
            let uv = egui::emath::RectTransform::from_to(
                self.screen,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            );
            image.add_rect_with_uv(band, uv.transform_rect(band), Color32::WHITE);
        } else {
            reserve(
                &mut image,
                if self.dedicated {
                    SCRIM.len()
                } else {
                    SCRIM.len() + 16
                },
            );
            let mut sample = |t: f32, scrim: f32, strength: f32| {
                // progressiveTextureBlurBand uses SrcOver. Fade the complete
                // layer without an offscreen copy: after the scrim, the image
                // must contribute opacity * (1 - scrim), even inside a fade.
                let amount = scrim * f32::from(self.color.a()) / 255.;
                let source = opacity * (1. - amount) / (1. - parent * opacity * amount);
                strip(
                    &mut image,
                    band,
                    t * height,
                    Color32::WHITE.gamma_multiply(source * strength),
                    Some(self.screen),
                );
            };
            if self.dedicated {
                for (t, a) in SCRIM {
                    sample(t, a, 1.);
                }
            } else {
                // Uniform texture fallback. Keep full strength across the
                // entire bottom slot, even if it covers most of the band.
                let mut index = 1;
                for (t, a) in SCRIM {
                    if t >= self.start {
                        break;
                    }
                    sample(t, a, 1.);
                }
                for i in 0..=16 {
                    let u = i as f32 / 16.;
                    let t = egui::lerp(self.start..=1., u);
                    while t > SCRIM[index].0 {
                        index += 1;
                    }
                    let (x, a) = SCRIM[index - 1];
                    let (y, b) = SCRIM[index];
                    sample(t, egui::remap(t, x..=y, a..=b), 1. - u);
                }
            }
        }
        Shape::Vec(vec![Shape::mesh(image), Shape::mesh(mask)])
    }
}

fn reserve(mesh: &mut Mesh, rows: usize) {
    mesh.reserve_vertices(2 * rows);
    mesh.reserve_triangles(2 * (rows - 1));
}

fn strip(mesh: &mut Mesh, band: Rect, y: f32, color: Color32, screen: Option<Rect>) {
    let n = mesh.vertices.len() as u32;
    for x in [band.left(), band.right()] {
        let pos = pos2(x, band.top() + y);
        let uv = screen.map_or(egui::epaint::WHITE_UV, |s| {
            ((pos - s.min) / s.size()).to_pos2()
        });
        mesh.vertices.push(Vertex { pos, uv, color });
    }
    if n > 0 {
        mesh.add_triangle(n - 2, n - 1, n);
        mesh.add_triangle(n, n - 1, n + 1);
    }
}
