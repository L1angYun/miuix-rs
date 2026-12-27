// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-ui's basic/Icon.kt (Apache-2.0).

//! Non-interactive Miuix icons with optional image descriptions.

use crate::{Palette, Symbol};
use egui::{
    Color32, ColorImage, Painter, Rect, Response, Sense, TextureHandle, TextureId, TextureOptions,
    Ui, Vec2, Widget, WidgetInfo, WidgetType,
    cache::{ComputerMut, FrameCache},
    load::SizedTexture,
    vec2,
};
use std::sync::{Arc, OnceLock};

const DEFAULT_SIZE: f32 = 24.0;
type Draw<'a> = Box<dyn FnOnce(&Painter, Rect, Option<Color32>) + 'a>;

enum Source<'a> {
    Symbol(Symbol),
    Bitmap(&'a ColorImage),
    Texture(SizedTexture),
    Painter(Option<Vec2>, Draw<'a>),
}

enum Tint<'a> {
    Content,
    Fixed(Option<Color32>),
    Dynamic(Box<dyn FnOnce() -> Option<Color32> + 'a>),
}

/// An image centered in its allocated bounds, preserving its aspect ratio.
/// By default the icon inherits the local content color. Use `.tint(None)`
/// for native colors and omit the description for a purely decorative icon.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Icon, Symbol};
/// ui.add(Icon::new(Symbol::Search).content_description("Search").size(28.0));
/// ui.add(Icon::new(Symbol::FavoritesFill).tint(None));
/// # }
/// ```
#[must_use = "Add the icon with ui.add(...) or ui.place(...)"]
pub struct Icon<'a> {
    source: Source<'a>,
    description: Option<&'a str>,
    tint: Tint<'a>,
    size: Option<Vec2>,
    weight: f32,
}

impl<'a> Icon<'a> {
    fn with_source(source: Source<'a>) -> Self {
        Self {
            source,
            description: None,
            tint: Tint::Content,
            size: None,
            weight: 330.0,
        }
    }

    /// A variable symbol with an intrinsic height of 24 points.
    pub fn new(symbol: Symbol) -> Self {
        Self::with_source(Source::Symbol(symbol))
    }

    /// A bitmap measured in physical pixels. Tinting uses the source alpha
    /// as a mask, so even a black silhouette takes the full tint color.
    pub fn from_bitmap(bitmap: &'a ColorImage) -> Self {
        Self::with_source(Source::Bitmap(bitmap))
    }

    /// An existing egui texture, supplied as `&TextureHandle` or a pair of
    /// `(TextureId, size_in_texels)`. The caller keeps the texture alive.
    /// egui multiplies texture colors by the tint. Supply a white alpha mask
    /// for exact recoloring or use [Self::from_bitmap] for colored sources.
    pub fn from_texture(texture: impl Into<SizedTexture>) -> Self {
        Self::with_source(Source::Texture(texture.into()))
    }

    /// A custom vector painter. Its optional intrinsic size is in points.
    /// The callback receives the clipped painter, centered fitted bounds,
    /// and either the resolved tint or `None` to preserve native colors.
    pub fn from_painter(
        intrinsic_size: Option<Vec2>,
        paint: impl FnOnce(&Painter, Rect, Option<Color32>) + 'a,
    ) -> Self {
        Self::with_source(Source::Painter(intrinsic_size, Box::new(paint)))
    }

    /// Describe a meaningful image to accessibility services.
    pub fn content_description(mut self, description: &'a str) -> Self {
        self.description = Some(description);
        self
    }

    /// Request a square layout box in points.
    pub fn size(self, side: f32) -> Self {
        self.exact_size(Vec2::splat(side))
    }

    /// Request a rectangular layout box. The source fits without cropping.
    pub fn exact_size(mut self, size: Vec2) -> Self {
        if size.is_finite() {
            self.size = Some(size.max(Vec2::ZERO));
        }
        self
    }

    /// Set the variable symbol weight (150–700). Other sources ignore it.
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    /// Replace the inherited color. Pass `None` to paint native colors.
    pub fn tint(mut self, color: impl Into<Option<Color32>>) -> Self {
        self.tint = Tint::Fixed(color.into());
        self
    }

    /// Sample an animated color only when the icon is painted. A producer
    /// returning `None` selects native colors for that frame.
    pub fn tint_with<C: Into<Option<Color32>>>(mut self, color: impl FnOnce() -> C + 'a) -> Self {
        self.tint = Tint::Dynamic(Box::new(move || color().into()));
        self
    }

    fn intrinsic_size(&self, pixels_per_point: f32) -> Option<Vec2> {
        let size = match &self.source {
            Source::Symbol(s) => vec2(DEFAULT_SIZE * s.width_ratio(), DEFAULT_SIZE),
            Source::Texture(t) => t.size / pixels_per_point,
            Source::Bitmap(b) => vec2(b.size[0] as f32, b.size[1] as f32) / pixels_per_point,
            Source::Painter(size, _) => (*size)?,
        };
        (size.is_finite() && size.min_elem() > 0.0).then_some(size)
    }
}

fn fit(source: Vec2, bounds: Vec2) -> Vec2 {
    source * (bounds / source).min_elem()
}

impl Widget for Icon<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let intrinsic = self.intrinsic_size(ui.pixels_per_point());
        let available = ui.available_size().max(Vec2::ZERO);
        let size = match (self.size, intrinsic) {
            (Some(size), _) => size.min(available),
            (None, Some(size)) => fit(size, size.min(available)),
            (None, None) => Vec2::splat(DEFAULT_SIZE).min(available),
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        if let Some(description) = self.description {
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Image, response.enabled(), description)
            });
        }
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return response;
        }
        let bounds = intrinsic.map_or(rect, |size| {
            Rect::from_center_size(rect.center(), fit(size, rect.size()))
        });
        let painter = ui.painter_at(rect);
        if !bounds.is_finite() || !bounds.is_positive() || !bounds.intersects(painter.clip_rect()) {
            return response;
        }
        let tint = match self.tint {
            Tint::Content => {
                // Palette::apply installs on_surface for egui text. MiuixTheme
                // uses on_background for icons unless a local color is supplied.
                let palette = Palette::of(ui);
                Some(
                    ui.visuals()
                        .override_text_color
                        .filter(|&color| color != palette.on_surface)
                        .unwrap_or(palette.on_background),
                )
            }
            Tint::Fixed(color) => color,
            Tint::Dynamic(produce) => produce(),
        };
        let draw_texture = |id| {
            painter.image(
                id,
                bounds,
                Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.0)),
                tint.unwrap_or(Color32::WHITE),
            );
        };
        match self.source {
            Source::Symbol(symbol) => symbol.paint_weighted(
                &painter,
                bounds,
                tint.or_else(|| symbol.default_color())
                    .unwrap_or(Color32::BLACK),
                self.weight,
            ),
            Source::Texture(texture) => draw_texture(texture.id),
            Source::Bitmap(bitmap) => {
                if let Some(id) = bitmap_texture(ui, bitmap, tint.is_some()) {
                    draw_texture(id);
                }
            }
            Source::Painter(_, draw) => draw(&painter, bounds, tint),
        }
        response
    }
}

// Retain one upload per visible bitmap and mask mode. FrameCache evicts
// unused handles. Upload outside the memory lock to avoid re-entering egui.
type Slot = Arc<OnceLock<TextureHandle>>;
#[derive(Default)]
struct BitmapSlots;
impl ComputerMut<([usize; 2], &[Color32], bool), Slot> for BitmapSlots {
    fn compute(&mut self, _: ([usize; 2], &[Color32], bool)) -> Slot {
        Slot::default()
    }
}

fn bitmap_texture(ui: &Ui, bitmap: &ColorImage, mask: bool) -> Option<TextureId> {
    let [w, h] = bitmap.size;
    if w == 0
        || h == 0
        || w.max(h) > ui.input(|i| i.max_texture_side)
        || w.checked_mul(h)? != bitmap.pixels.len()
    {
        return None;
    }
    let slot = ui.memory_mut(|memory| {
        memory.caches.cache::<FrameCache<Slot, BitmapSlots>>().get((
            bitmap.size,
            bitmap.pixels.as_slice(),
            mask,
        ))
    });
    let handle = slot.get_or_init(|| {
        let mut image = bitmap.clone();
        if mask {
            for pixel in &mut image.pixels {
                *pixel = Color32::from_white_alpha(pixel.a());
            }
        }
        ui.ctx()
            .load_texture("miuix::Icon", image, TextureOptions::LINEAR)
    });
    Some(handle.id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Frame, FullOutput, Pos2, RawInput, Shape,
        epaint::{ImageData, Mesh},
    };

    fn draw(ctx: &Context, mut content: impl FnMut(&mut Ui)) -> FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(320.0))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, &mut content);
            },
        )
    }

    fn images(output: &FullOutput) -> Vec<&Mesh> {
        output
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) => Some(mesh.as_ref()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn texture_fits_and_centers_inside_the_allocated_square() {
        let id = TextureId::User(42);
        let mut allocated = Rect::NOTHING;
        let output = draw(&Context::default(), |ui| {
            let response = ui.add(
                Icon::from_texture((id, vec2(40.0, 20.0)))
                    .size(64.0)
                    .content_description("Landscape")
                    .tint(None),
            );
            assert!(!response.sense.interactive());
            allocated = response.rect;
        });
        let mesh = images(&output)[0];
        assert_eq!(allocated.size(), Vec2::splat(64.0));
        assert_eq!(mesh.texture_id, id);
        assert_eq!(
            mesh.calc_bounds(),
            Rect::from_center_size(allocated.center(), vec2(64.0, 32.0))
        );
        assert!(mesh.vertices.iter().all(|v| v.color == Color32::WHITE));
    }

    #[test]
    fn physical_texture_pixels_and_logical_painter_points_measure_at_high_dpi() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(2.0);
        let output = draw(&ctx, |ui| {
            let texture = ui.add(Icon::from_texture((TextureId::User(1), vec2(64.0, 32.0))));
            assert_eq!(texture.rect.size(), vec2(32.0, 16.0));
            let custom = ui.add(
                Icon::from_painter(Some(vec2(80.0, 40.0)), |_, rect, _| {
                    assert_eq!(rect.size(), vec2(40.0, 20.0));
                })
                .exact_size(vec2(40.0, 50.0)),
            );
            assert_eq!(custom.rect.size(), vec2(40.0, 50.0));
        });
        assert_eq!(images(&output)[0].calc_bounds().size(), vec2(32.0, 16.0));
    }

    #[test]
    fn symbol_keeps_native_width_and_uses_content_or_intrinsic_color() {
        let ctx = Context::default();
        Palette::DARK.apply(&ctx);
        let output = draw(&ctx, |ui| {
            let narrow = ui.add(Icon::new(Symbol::Next));
            assert!(narrow.rect.width() < 24.0);
            assert_eq!(narrow.rect.height(), 24.0);
            ui.add(Icon::new(Symbol::FavoritesFill).weight(150.0).tint(None));
            ui.visuals_mut().override_text_color = Some(Color32::GREEN);
            ui.add(Icon::new(Symbol::FavoritesFill).weight(700.0));
        });
        let icons = images(&output);
        assert_eq!(icons[0].vertices[0].color, Palette::DARK.on_background);
        assert_eq!(
            icons[1].vertices[0].color,
            Symbol::FavoritesFill.default_color().unwrap()
        );
        assert_eq!(icons[2].vertices[0].color, Color32::GREEN);
        assert_ne!(icons[1].texture_id, icons[2].texture_id);
    }

    #[test]
    fn changing_bitmap_tint_reuses_the_alpha_mask_and_preserves_native_pixels() {
        let ctx = Context::default();
        let bitmap = ColorImage::new([2, 1], vec![Color32::BLACK, Color32::from_black_alpha(77)]);
        let frame = |tint: Option<Color32>| {
            draw(&ctx, |ui| {
                ui.add(Icon::from_bitmap(&bitmap).size(32.0).tint_with(|| tint));
            })
        };
        let pixels = |out: &FullOutput| {
            let id = images(out)[0].texture_id;
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(key, _)| *key == id)
                .unwrap();
            let ImageData::Color(image) = &delta.image;
            image.pixels.clone()
        };
        let first = frame(Some(Color32::RED));
        let mask = images(&first)[0].texture_id;
        assert_eq!(
            pixels(&first),
            [Color32::WHITE, Color32::from_white_alpha(77)]
        );
        let next = frame(Some(Color32::BLUE));
        assert_eq!(images(&next)[0].texture_id, mask);
        assert_eq!(images(&next)[0].vertices[0].color, Color32::BLUE);
        assert!(!next.textures_delta.set.iter().any(|(id, _)| *id == mask));
        let native = frame(None);
        assert_eq!(pixels(&native), bitmap.pixels);
        assert!(native.textures_delta.free.contains(&mask));
    }

    #[test]
    fn custom_painter_falls_back_to_24_points_and_skips_clipped_producers() {
        let mut calls = 0;
        let _ = draw(&Context::default(), |ui| {
            for size in [None, Some(Vec2::splat(f32::INFINITY))] {
                ui.add(
                    Icon::from_painter(size, |painter, rect, tint| {
                        assert_eq!(rect.size(), Vec2::splat(24.0));
                        assert_eq!(tint, None);
                        painter.rect_filled(rect, 0.0, Color32::BLUE);
                        calls += 1;
                    })
                    .tint(None),
                );
            }
            ui.set_clip_rect(Rect::NOTHING);
            ui.add(Icon::new(Symbol::Search).tint_with(|| -> Color32 { panic!("clipped icon") }));
        });
        assert_eq!(calls, 2);
    }
}
